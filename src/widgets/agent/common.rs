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
use crate::{Widget, widgets::TextBox};
use std::{collections::HashMap, rc::Rc, sync::Arc};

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
pub(crate) fn wrapped(text: &str, size: f32, width: f32) -> Arc<TextLayout> {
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
    /// One option of a set; the picked one has a stronger edge and a selected fill.
    Choice(bool),
    /// A text field of [`Model::fields`] with the same key, laid out in the stop's rectangle.
    Field,
}

/// A text field a [`Model`] hosts. It takes part in the widget's Tab order as the stop with `key`.
#[derive(Debug)]
pub(crate) struct Field {
    pub key: u64,
    pub input: TextBox,
}

/// Paints what the other commands cannot say. Clones share the closure.
#[derive(Clone)]
pub(crate) struct Painter(Rc<PaintFn>);
type PaintFn = dyn Fn(&mut Canvas<'_>, &UiContext<'_>);

impl std::fmt::Debug for Painter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Painter")
    }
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
    /// Whether Tab stops here. Off for the other options of a set, which arrow keys reach.
    pub tab: bool,
    pub shortcut: Option<String>,
    pub description: Option<String>,
    pub passive: bool,
    /// States and values beyond the name, role and description.
    pub semantics: Option<Box<Semantics>>,
    /// Room left and right of a hosted field inside the rectangle.
    pub pad: f32,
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
            tab: true,
            shortcut: None,
            description: None,
            passive: false,
            semantics: None,
            pad: 0.,
        }
    }
    /// Replaces the generated semantics. The name is filled in when `s` has none.
    pub fn semantics(mut self, s: Semantics) -> Self {
        if let Some(role) = s.role {
            self.role = role;
        }
        self.semantics = Some(Box::new(s));
        self
    }
    /// Hosts the field with the same key, `pad` inside the rectangle on both sides.
    pub fn field(mut self, pad: f32) -> Self {
        self.pad = pad;
        self.chrome(Chrome::Field)
    }
    /// Shows `text` instead of the accessible name.
    pub fn labelled(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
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
    pub fn skip_tab(mut self) -> Self {
        self.tab = false;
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
    /// Semibold single-line text.
    Strong {
        r: Rect,
        text: String,
        size: f32,
        ink: Color,
    },
    Draw(Painter),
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
    pub fn strong(&mut self, r: Rect, text: &str, size: f32, ink: Color) {
        if !text.is_empty() {
            self.cmds.push(Cmd::Strong {
                r,
                text: text.to_owned(),
                size,
                ink,
            });
        }
    }
    /// Adds a custom painting step.
    pub fn draw(&mut self, paint: impl Fn(&mut Canvas<'_>, &UiContext<'_>) + 'static) {
        self.cmds.push(Cmd::Draw(Painter(Rc::new(paint))));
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
                Cmd::Strong { r, text, size, ink } => {
                    crate::widgets::line_label(
                        c,
                        *r,
                        text,
                        *size,
                        FontWeight::SemiBold,
                        *ink,
                        false,
                    );
                }
                Cmd::Draw(painter) => (painter.0)(c, ctx),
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
                                // High contrast knows ink and paper only. Pale ink stays ink.
                                p.muted.with_alpha(0.5)
                            } else if hot {
                                p.text
                            } else {
                                p.muted
                            };
                            symbol(c, r, icon, ink, ctx);
                        }
                        Chrome::Choice(on) => {
                            let fill = if down {
                                p.press
                            } else if on {
                                p.selected
                            } else if hot {
                                p.hover
                            } else {
                                p.surface_control
                            };
                            c.fill_rounded_rect(s.rect, radii, fill);
                            let (w, edge) = if on {
                                (t.input_border_width(), p.text)
                            } else {
                                (t.border_width(), p.control_border(hot))
                            };
                            c.stroke_rounded_rect(s.rect, radii, w, edge);
                            label(
                                c,
                                s.rect.inset(crate::Insets::symmetric(t.spacing.s2, 0.)),
                                &s.text,
                                metrics(ctx).copy,
                                if s.disabled { p.muted } else { p.text },
                                true,
                            );
                        }
                        Chrome::Bare | Chrome::Field => {}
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
        if !layout.line_text(i).is_empty() {
            c.draw_text_line(&layout, i, Point::new(r.x, top), ink);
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
    /// Where the focused stop was when it went away. Until the person moves on from there,
    /// nothing has the focus, so a key meant for the old stop never reaches another one.
    lost: Option<usize>,
}

impl Nav {
    pub fn id(&mut self, key: u64) -> WidgetId {
        *self.ids.entry(key).or_insert_with(WidgetId::next)
    }
    pub fn key_for(&self, id: WidgetId) -> Option<u64> {
        self.ids.iter().find(|(_, v)| **v == id).map(|(k, _)| *k)
    }
    /// Retire assistive identities before reassigning a group of keys.
    pub fn forget_ids(&mut self, keys: std::ops::Range<u64>) {
        self.ids.retain(|key, _| !keys.contains(key));
    }
    pub fn stop(&self, key: u64) -> Option<&Stop> {
        self.stops.iter().find(|s| s.key == key)
    }
    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }
    /// Adopts the document's stops that fit inside `within`. `focused` says whether the widget
    /// has the focus.
    pub fn sync(&mut self, doc: &Doc, within: Rect, focused: bool) {
        let was = self.focus.and_then(|k| self.place(k));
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
        match self.focus.map(|k| self.stop(k).map(|s| s.disabled)) {
            Some(None) => {
                self.focus = None;
                self.lost = focused.then_some(was.unwrap_or(0));
            }
            Some(Some(true)) if !focused => self.focus = None,
            // The first stop had the focus without being asked for. It keeps it when another
            // one takes its place at the front.
            None if focused && self.lost.is_none() => {
                self.focus = self.enabled(false).first().copied();
            }
            _ => {}
        }
        if self.hover.is_some_and(|k| self.stop(k).is_none()) {
            self.hover = None;
        }
    }
    /// How many stops come before `key`. Text that is only read aloud comes and goes too often to
    /// count.
    fn place(&self, key: u64) -> Option<usize> {
        let mut stops = self.stops.iter().filter(|s| !s.passive);
        stops.position(|s| s.key == key)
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
            .filter(|s| !s.disabled && !s.passive && if arrows { s.arrow } else { s.tab })
            .map(|s| s.key)
            .collect()
    }
    /// The stop that shows keyboard focus while the widget owns focus. A stop that got disabled
    /// keeps it, and does nothing; one that went away leaves it to nobody.
    pub fn focus_key(&self, ctx: &UiContext<'_>, own: WidgetId) -> Option<u64> {
        if !ctx.is_focused(own) {
            return None;
        }
        match (self.focus, self.lost) {
            (Some(k), _) => self.stop(k).map(|s| s.key),
            (None, Some(_)) => None,
            (None, None) => self.enabled(false).first().copied(),
        }
    }
    /// Moves focus to `key`.
    pub fn focus_on(&mut self, key: u64) {
        self.focus = Some(key);
        self.lost = None;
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
                        self.focus_on(k);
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
                self.lost = None;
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
        // Where the focus is, or was, among all stops.
        let from = current.and_then(|k| self.place(k)).or(self.lost);
        let ahead = |order: &[u64], from: usize| {
            let passed = |k: &&u64| self.place(**k) < Some(from);
            order.iter().filter(passed).count()
        };
        let step = |order: &[u64], delta: isize, wrap_out: bool| -> Option<Option<u64>> {
            let cur = current.and_then(|k| order.iter().position(|&x| x == k));
            let next = match (cur, from) {
                (None, Some(from)) => {
                    // From an option Tab skips: on to the stop after or before it.
                    let before = ahead(order, from) as isize;
                    if delta > 0 { before } else { before - 1 }
                }
                _ => cur.unwrap_or(0) as isize + delta,
            };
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
                        self.focus_on(k);
                        (repaint_focus(), None)
                    }
                    _ => {
                        // Leaving the widget: let the container advance focus.
                        self.focus = None;
                        self.lost = None;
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
                let at = current.and_then(|k| order.iter().position(|&x| x == k));
                // From a stop the arrows do not visit, they go to the nearest one they do.
                let before = from.map_or(0, |from| ahead(&order, from));
                let to = match key {
                    Key::ArrowDown => at.map_or(before, |i| i + 1).min(order.len() - 1),
                    Key::ArrowUp => at.unwrap_or(before).saturating_sub(1),
                    Key::Home => 0,
                    _ => order.len() - 1,
                };
                self.focus_on(order[to]);
                (repaint_focus(), None)
            }
            Key::Enter | Key::Character(' ') => match current {
                Some(k) if self.stop(k).is_some_and(|s| !s.disabled) => {
                    self.focus_on(k);
                    (EventResponse::HANDLED_REPAINT, Some(k))
                }
                // Meant for a stop that is disabled or gone; not for whatever is around us.
                _ if self.focus.is_some() || self.lost.is_some() => (
                    EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    },
                    None,
                ),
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
    /// A theme of its own instead of the one of the app.
    fn dress(&self, _ctx: &UiContext<'_>) -> Option<Theme> {
        None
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
    /// Text fields the widget hosts; a field is live while the document has a stop with its key.
    fn fields(&self) -> &[Field] {
        &[]
    }
    fn fields_mut(&mut self) -> &mut [Field] {
        &mut []
    }
    /// An assistive increment or decrement of stop `key`.
    fn adjust(&mut self, _key: u64, _up: bool, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    /// The gesture of a phone that goes back, on a widget whose semantics offer it.
    fn leave(&mut self, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    /// The text of field `key` changed.
    fn edited(&mut self, _key: u64, _ctx: &UiContext<'_>) {}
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

fn dressed<'a>(own: Option<&'a Theme>, ctx: &UiContext<'a>) -> UiContext<'a> {
    UiContext {
        theme: own.unwrap_or(ctx.theme),
        ..*ctx
    }
}

pub(crate) fn model_layout<M: Model>(m: &mut M, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
    let dress = m.dress(ctx);
    let ctx = &dressed(dress.as_ref(), ctx);
    let doc = m.build_bounded(Point::new(r.x, r.y), r.width, r.height, ctx);
    m.laid_out(&doc);
    let animating = m.animating(ctx);
    m.shell_mut().animating = animating;
    let semantics = m.semantics();
    let name = m.node_name();
    let own = m.shell().id;
    let sh = m.shell_mut();
    sh.bounds = r;
    sh.nav.sync(&doc, r, ctx.is_focused(own));
    let t = ctx.theme;
    let p = &t.palette;
    let mut children = Vec::new();
    let stops = sh.nav.stops().to_vec();
    let typing = stops
        .iter()
        .any(|s| matches!(s.chrome, Chrome::Field))
        .then(|| sh.nav.focus_key(ctx, own))
        .flatten();
    for s in stops {
        if matches!(s.chrome, Chrome::Field) {
            if let Some(f) = m.fields_mut().iter_mut().find(|f| f.key == s.key) {
                let ctx = field_ctx(ctx, f, typing);
                let r = s.rect.inset(crate::Insets::symmetric(s.pad, 0.));
                let mut node = f.input.layout(r, &ctx);
                // The frame is what a person sees and presses, icon and padding included.
                node.bounds = s.rect;
                children.push(node);
                continue;
            }
        }
        let sh = m.shell_mut();
        let id = sh.nav.id(s.key);
        let (ink, fill, ui) = match s.chrome {
            Chrome::Button(v) => {
                let (ink, fill, _) = button_colors(v, false, false, s.disabled, t);
                (ink, if fill.a == 0 { p.surface } else { fill }, false)
            }
            Chrome::Icon(_) => (p.muted, p.surface, true),
            Chrome::Choice(true) => (p.text, p.selected, false),
            _ => (p.text, p.surface, false),
        };
        let mut sem = s
            .semantics
            .clone()
            .map_or_else(|| Semantics::new(s.role), |s| *s);
        if sem.name.is_none() {
            sem = sem.named(&s.name);
        }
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
    let dress = m.dress(ctx);
    let ctx = &dressed(dress.as_ref(), ctx);
    let b = m.shell().bounds;
    let doc = m.build_bounded(Point::new(b.x, b.y), b.width, b.height, ctx);
    let nav = &m.shell().nav;
    doc.paint(c, ctx, nav, m.shell().id, b);
    if !m.fields().is_empty() {
        let typing = nav.focus_key(ctx, m.shell().id);
        c.push_clip(b);
        for f in m.fields().iter().filter(|f| nav.stop(f.key).is_some()) {
            f.input.paint(c, &field_ctx(ctx, f, typing));
        }
        c.pop_clip();
    }
}

/// The context a hosted field sees: it owns focus while it is the current stop. The document draws
/// the keyboard ring.
fn field_ctx<'a>(ctx: &UiContext<'a>, f: &Field, typing: Option<u64>) -> UiContext<'a> {
    UiContext {
        focused: (typing == Some(f.key)).then(|| f.input.id()),
        focus_visible: false,
        ..*ctx
    }
}

/// The key of the hosted field that has the caret.
fn typing_in<M: Model>(m: &M, ctx: &UiContext<'_>) -> Option<u64> {
    let key = m.shell().nav.focus_key(ctx, m.shell().id)?;
    m.fields().iter().any(|f| f.key == key).then_some(key)
}

/// Whether an input method is composing in the hosted field with the caret. Until it is done,
/// Enter and Escape belong to it.
fn composing<M: Model>(m: &M, ctx: &UiContext<'_>) -> bool {
    typing_in(m, ctx).is_some_and(|key| {
        let mut fields = m.fields().iter();
        fields.any(|f| f.key == key && f.input.composition().is_some())
    })
}

/// Sends `e` to the hosted fields that are on screen. Keys and text reach only the one with the
/// caret.
fn fields_event<M: Model>(m: &mut M, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
    let typing = typing_in(m, ctx);
    let live: Vec<u64> = m
        .fields()
        .iter()
        .map(|f| f.key)
        .filter(|k| m.shell().nav.stop(*k).is_some())
        .collect();
    let pointer = matches!(
        e,
        Event::PointerMove(_)
            | Event::PointerDown { .. }
            | Event::PointerUp { .. }
            | Event::MultiClick { .. }
            | Event::FocusLost
    );
    let mut resp = EventResponse::IGNORED;
    let mut changed = Vec::new();
    for f in m.fields_mut().iter_mut().filter(|f| live.contains(&f.key)) {
        if pointer || typing == Some(f.key) {
            let before = f.input.value().to_owned();
            let mut r = f.input.handle_event(e, &field_ctx(ctx, f, typing));
            // Leaving a field for another part of the widget is not leaving the widget.
            r.release_focus = false;
            resp = resp.merge(r);
            if f.input.value() != before {
                changed.push(f.key);
            }
        }
    }
    for key in changed {
        m.edited(key, ctx);
    }
    resp
}

pub(crate) fn model_event<M: Model>(m: &mut M, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
    let hosts_fields = !m.fields().is_empty();
    let mut resp = if let Event::Tick { dt_ms } = e {
        let resp = m.tick(*dt_ms, ctx);
        if hosts_fields {
            resp.merge(fields_event(m, e, ctx))
        } else {
            resp
        }
    } else if let Some(r) = (!composing(m, ctx)).then(|| m.pre_event(e, ctx)).flatten() {
        r
    } else {
        let first = if hosts_fields {
            fields_event(m, e, ctx)
        } else {
            EventResponse::IGNORED
        };
        // A key the field used, and every character meant for it, stops here.
        let typed = matches!(
            e,
            Event::KeyDown {
                key: Key::Character(_),
                ..
            }
        ) && hosts_fields
            && typing_in(m, ctx).is_some();
        if (first.handled && matches!(e, Event::KeyDown { .. })) || typed {
            first
        } else {
            let own = m.shell().id;
            let (resp, act) = m.shell_mut().nav.handle(e, ctx, own);
            let resp = first.merge(resp);
            match act {
                Some(k) => resp.merge(m.activate(k, ctx)),
                None => resp,
            }
        }
    };
    // The event may have ended an animation without another layout.
    let animating = m.animating(ctx);
    m.shell_mut().animating = animating;
    resp.request_tick |= animating;
    resp
}

/// The caret of the hosted field being typed in.
pub(crate) fn model_caret<M: Model>(m: &M, ctx: &UiContext<'_>) -> Option<Rect> {
    let key = typing_in(m, ctx)?;
    let f = m.fields().iter().find(|f| f.key == key)?;
    f.input.ime_cursor_rect(&field_ctx(ctx, f, Some(key)))
}

pub(crate) fn model_action<M: Model>(
    m: &mut M,
    target: WidgetId,
    action: &AccessAction,
    ctx: &UiContext<'_>,
) -> EventResponse {
    if let AccessAction::Back(phase) = action {
        return match phase {
            crate::BackPhase::Done if target == m.shell().id => m.leave(ctx),
            _ => EventResponse::IGNORED,
        };
    }
    if let Some(i) = m.fields().iter().position(|f| f.input.id() == target) {
        let key = m.fields()[i].key;
        if m.shell().nav.stop(key).is_none() {
            return EventResponse::IGNORED;
        }
        m.shell_mut().nav.focus_on(key);
        let f = &mut m.fields_mut()[i];
        let before = f.input.value().to_owned();
        let ctx = field_ctx(ctx, f, Some(key));
        let resp = f.input.handle_accessibility_action(target, action, &ctx);
        if f.input.value() != before {
            m.edited(key, &ctx);
        }
        return resp;
    }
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
        AccessAction::Increment | AccessAction::Decrement => {
            m.shell_mut().nav.focus_on(key);
            focus.merge(m.adjust(key, matches!(action, AccessAction::Increment), ctx))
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
            fn ime_cursor_rect(&self, ctx: &crate::UiContext<'_>) -> Option<crate::Rect> {
                $crate::widgets::agent::common::model_caret(self, ctx)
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
