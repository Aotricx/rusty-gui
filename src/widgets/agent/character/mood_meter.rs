//! How sure or how busy an agent is, told by a small face and words.
use super::{
    MAX_SENTENCE, held,
    ink::{Digest, Inks, Pen, bow, leaf, lerp, oval, picture, pt},
    pose::FRAME_MS,
    reaction::{centered, head},
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Key, LayoutNode, LivePoliteness, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext,
    Widget, WidgetId, WidgetRole,
    animation::{Animated, Easing, Pace},
    font,
    graphics::GeometryCache,
    input::CursorIcon,
    text::{TextLayout, WrapMode, with_shared_line_cache},
    untrusted::display_text,
    widgets::{
        agent::{chat_kit::text_w, kit::chevron},
        line_label,
    },
};
use std::{f32::consts::PI, sync::Arc};

/// Steps of the scale, and words for them.
const STEPS: usize = 5;

/// What a [`MoodMeter`] measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MoodScale {
    /// How sure the agent is of its answer.
    #[default]
    Confidence,
    /// How much it has to do at once.
    Load,
}
impl MoodScale {
    /// Name of the scale.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Confidence => "Confidence",
            Self::Load => "Load",
        }
    }
    const fn words(self) -> [&'static str; STEPS] {
        match self {
            Self::Confidence => ["Guessing", "Unsure", "Fairly sure", "Sure", "Certain"],
            Self::Load => ["Free", "Light", "Busy", "Stretched", "Overloaded"],
        }
    }
}

/// One reason behind a reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoodReason {
    /// The words.
    pub text: String,
    /// Whether it raises the value (`true`) or lowers it.
    pub raises: bool,
}
impl MoodReason {
    /// Something that raises the value.
    #[must_use]
    pub fn up(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            raises: true,
        }
    }
    /// Something that lowers it.
    #[must_use]
    pub fn down(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            raises: false,
        }
    }
}

/// A small face, a word and five steps that say how confident or how loaded an agent is.
///
/// The face changes with the value and not only with the step: worried brows turn into a calm
/// smile as confidence rises, and a relaxed look into clenched teeth and a drop of sweat as load
/// does. The word names the step, the filled steps show it, and assistive technology reads word
/// and percentage. With reasons given, the row opens to show them, each marked plus or minus.
///
/// Models are poor judges of themselves. Feed a measured value where you have one, and keep the
/// reasons concrete.
///
/// ```
/// use rusty_gui::{MoodMeter, MoodReason, MoodScale};
/// let mut sure = MoodMeter::new(MoodScale::Confidence, 0.72).with_reasons([
///     MoodReason::up("Three sources agree"),
///     MoodReason::down("The newest one is from last spring"),
/// ]);
/// sure.set_value(0.9);
/// ```
#[derive(Debug)]
pub struct MoodMeter {
    id: WidgetId,
    scale: MoodScale,
    value: f32,
    known: bool,
    shown: Animated<f32>,
    reasons: Vec<MoodReason>,
    open: bool,
    changed: bool,
    hover: bool,
    pressed: bool,
    bounds: Rect,
    header: Rect,
    motion: bool,
    cache: GeometryCache,
}
/// Most reasons spelled out. More than this explains nothing.
const MOST_REASONS: usize = 40;

/// Where the reasons stand.
#[derive(Debug, Default)]
struct Rows {
    shown: Vec<Rect>,
    rest: Option<Rect>,
    height: f32,
}

impl MoodMeter {
    /// A reading in `0.0..=1.0`. Values outside are held to that range and NaN counts as zero.
    #[must_use]
    pub fn new(scale: MoodScale, value: f32) -> Self {
        let value = tidy(value);
        Self {
            id: WidgetId::next(),
            scale,
            value,
            known: true,
            shown: Animated::new(value, Pace::Slow, Easing::EaseInOutCubic),
            reasons: Vec::new(),
            open: false,
            changed: false,
            hover: false,
            pressed: false,
            bounds: Rect::ZERO,
            header: Rect::ZERO,
            motion: true,
            cache: GeometryCache::new(),
        }
    }
    /// Reasons for the reading. With any, the row can be opened.
    #[must_use]
    pub fn with_reasons(mut self, reasons: impl IntoIterator<Item = MoodReason>) -> Self {
        self.set_reasons(reasons);
        self
    }
    /// Shows the reasons from the start.
    #[must_use]
    pub fn with_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Replaces the reasons. Where there is no room for all of them, a last line says how many
    /// are missing.
    pub fn set_reasons(&mut self, reasons: impl IntoIterator<Item = MoodReason>) {
        self.reasons = reasons
            .into_iter()
            .map(|r| MoodReason {
                text: held(r.text, MAX_SENTENCE),
                ..r
            })
            .collect();
    }
    /// No measurement yet. The reasons can still explain why.
    #[must_use]
    pub fn unknown(scale: MoodScale) -> Self {
        Self {
            known: false,
            ..Self::new(scale, 0.)
        }
    }
    /// Withdraw a stale reading immediately.
    pub fn clear_reading(&mut self) {
        self.known = false;
        self.value = 0.;
        self.shown.snap_to(0.);
    }
    /// The measurement, if available.
    #[must_use]
    pub fn reading(&self) -> Option<f32> {
        self.known.then_some(self.value)
    }
    /// Changes the reading. The face eases to its new look.
    pub fn set_value(&mut self, value: f32) {
        self.value = tidy(value);
        if !self.known {
            self.known = true;
            self.shown.snap_to(self.value);
            return;
        }
        let motion = crate::theme::Motion {
            reduced: !self.motion,
            ..Default::default()
        };
        self.shown.set_target(self.value, &motion);
    }
    /// Numeric value, or zero if unknown. Use [Self::reading] to distinguish these.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }
    /// Word for the current step.
    #[must_use]
    pub fn word(&self) -> &'static str {
        if self.known {
            self.scale.words()[self.step()]
        } else {
            "Unknown"
        }
    }
    /// Whether the reasons show.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open && !self.reasons.is_empty()
    }
    /// Whether the person opened or closed the reasons since the last call.
    pub fn take_toggled(&mut self) -> Option<bool> {
        std::mem::take(&mut self.changed).then_some(self.open)
    }
    fn step(&self) -> usize {
        ((self.value * STEPS as f32) as usize).min(STEPS - 1)
    }
    fn toggle(&mut self) {
        self.open = !self.open;
        self.changed = true;
    }
    fn can_open(&self) -> bool {
        !self.reasons.is_empty()
    }
    fn face(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
            .max(ctx.theme.spacing.s8 + ctx.theme.spacing.s1)
    }
    fn text_height(t: &Theme) -> f32 {
        font::line_height(t.type_scale.label) + t.spacing.s1 + Self::bar(t)
    }
    fn bar(t: &Theme) -> f32 {
        t.spacing.s1_5
    }
    fn header_height(ctx: &UiContext<'_>) -> f32 {
        Self::face(ctx).max(Self::text_height(ctx.theme)) + 2. * ctx.theme.spacing.s1
    }
    /// Text column of the reasons.
    fn reason_width(width: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        (width - s.s1 - Self::face(ctx) - s.s3 - s.s2).max(1.)
    }
    fn reason(text: &str, width: f32, ctx: &UiContext<'_>) -> Arc<TextLayout> {
        with_shared_line_cache(|cache| {
            cache.layout(
                &display_text(text),
                ctx.theme.type_scale.copy,
                FontWeight::Regular,
                WrapMode::Word,
                Some(width),
                1.,
            )
        })
    }
    /// Rows of the reasons beneath a header that ends at `top`, down to `bottom`, and the row
    /// that counts those without room.
    fn rows(&self, x: f32, top: f32, width: f32, bottom: f32, ctx: &UiContext<'_>) -> Rows {
        let mut out = Rows::default();
        if !self.is_open() {
            return out;
        }
        let s = ctx.theme.spacing;
        let wide = Self::reason_width(width, ctx);
        let line = font::line_height(ctx.theme.type_scale.copy);
        let x = x + s.s1 + Self::face(ctx) + s.s3;
        let mut y = top + s.s1;
        for (n, reason) in self.reasons.iter().enumerate() {
            let h = Self::reason(&reason.text, wide, ctx).size.height;
            let last = n + 1 == self.reasons.len();
            // Every row but the last leaves room for the line that counts the rest.
            let need = if last { h } else { h + s.s1 + line };
            if n == MOST_REASONS || y + need > bottom + 0.5 {
                out.rest = Some(Rect::new(x, y, wide, line));
                y += line + s.s1;
                break;
            }
            out.shown.push(Rect::new(x, y, wide, h));
            y += h + s.s1;
        }
        out.height = y - top;
        out
    }
    fn missing(&self, rows: &Rows) -> String {
        let n = self.reasons.len() - rows.shown.len();
        format!("{n} more {}", if n == 1 { "reason" } else { "reasons" })
    }
    fn natural_width(&self, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let s = t.spacing;
        let words = self
            .scale
            .words()
            .iter()
            .map(|w| text_w(w, t.type_scale.label, FontWeight::SemiBold))
            .fold(0., f32::max);
        let name = text_w(self.scale.label(), t.type_scale.label, FontWeight::Regular);
        let arrow = if self.can_open() { s.s6 } else { 0. };
        (s.s1 + Self::face(ctx) + s.s2 + (words + s.s4 + name).max(s.s8 * 4.) + s.s2 + arrow).ceil()
    }
}

fn tidy(value: f32) -> f32 {
    if value.is_nan() {
        0.
    } else {
        value.clamp(0., 1.)
    }
}

/// The face for `value` on `scale`, 100 units across.
fn draw_face(pen: &mut Pen<'_>, i: &Inks, scale: MoodScale, value: f32) {
    // `ease` is how well the agent feels: sure of itself, or with time to spare.
    let ease = match scale {
        MoodScale::Confidence => value,
        MoodScale::Load => 1. - value,
    };
    let worry = (1. - ease * 1.7).clamp(0., 1.);
    let joy = ((ease - 0.45) / 0.55).clamp(0., 1.);
    head(pen, i);
    for side in [-1., 1.] {
        pen.fill(
            &oval(side * 25., 10., 6., 4.),
            i.blush.with_alpha(0.25 + 0.45 * joy),
        );
    }
    let strain = scale == MoodScale::Load && value > 0.62;
    let squeeze = if strain { (value - 0.62) / 0.38 } else { 0. };
    // A confident look rests; a doubtful one goes to the side.
    let aside = if scale == MoodScale::Confidence {
        4.5 * worry
    } else {
        0.
    };
    for side in [-1., 1.] {
        let x = side * 14.5 + aside;
        let y = -4. - aside * 0.5;
        let open = lerp(8.4, 5.2, squeeze) * lerp(1., 0.94, joy);
        if joy > 0.63 {
            pen.stroke(
                &bow(pt(x - 7.5, y + 2.), pt(x, y - 7.5), pt(x + 7.5, y + 2.)),
                pen.weight * 1.05,
                i.face,
            );
        } else {
            pen.fill(&oval(x, y, 6., open), i.face);
            pen.fill(&oval(x - 1.6, y - open * 0.36, 2.3, 2.5), i.shine);
        }
        let tilt = 5.5 * worry * side;
        let press = 3.5 * squeeze * side;
        if worry > 0.04 || squeeze > 0. {
            let top = y - 15.5 + 3. * squeeze;
            // Doubt lifts the inner end, strain the outer one.
            let inner = tilt - press;
            pen.stroke(
                &bow(
                    pt(x - 7., top - inner * 0.5),
                    pt(x, top - 1.8),
                    pt(x + 7., top + inner * 0.5),
                ),
                pen.weight * 0.85,
                i.face,
            );
        }
    }
    let mx = aside * 0.7;
    if strain {
        // Clenched teeth.
        let (w, h) = (11. + 2. * squeeze, 4.2 + 1.8 * squeeze);
        pen.shape(
            &super::ink::slab(mx - w, 16., w * 2., h * 2., h * 0.8),
            i.shine,
            i.face,
        );
        for x in [-0.45, 0., 0.45] {
            pen.stroke(
                &super::ink::polyline(&[(mx + x * w, 17.), (mx + x * w, 15. + h * 2.)]),
                pen.weight * 0.35,
                i.face,
            );
        }
        pen.shape(
            &leaf(pt(33., -34.), PI, 11. + 9. * squeeze, 8. + 5. * squeeze),
            i.accent,
            i.line,
        );
    } else {
        let curve = lerp(-6., 11., ease);
        let half = lerp(8., 12., joy);
        pen.stroke(
            &bow(
                pt(mx - half, 19. - curve * 0.3),
                pt(mx, 19. + curve * 0.9),
                pt(mx + half, 19. - curve * 0.3 - 3. * worry),
            ),
            pen.weight,
            i.face,
        );
    }
}

impl Widget for MoodMeter {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.motion && self.shown.active()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.wants_tick().then_some(FRAME_MS * 0.5)
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let mut width = self.natural_width(ctx);
        if self.is_open() {
            width = width.max(ctx.theme.spacing.s8 * 9.);
        }
        let width = width.min(c.max_width);
        c.constrain(Size::new(
            width,
            Self::header_height(ctx) + self.rows(0., 0., width, f32::INFINITY, ctx).height,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        self.motion = !t.motion.reduced;
        self.shown.advance(0., &t.motion);
        self.bounds = r;
        self.header = Rect::new(r.x, r.y, r.width, Self::header_height(ctx).min(r.height));
        let said = if self.known {
            format!("{}, {:.0}%", self.word(), self.value * 100.)
        } else {
            self.word().to_owned()
        };
        let mut s = Semantics::new(if self.can_open() {
            AccessRole::Button
        } else {
            AccessRole::Status
        })
        .named(self.scale.label())
        .with_text_value(said)
        .live(LivePoliteness::Polite);
        if self.can_open() {
            s = s.expanded(self.is_open()).described("Reasons");
        }
        let header = LayoutNode::new(
            self.id,
            self.scale.label(),
            if self.can_open() {
                WidgetRole::Control
            } else {
                WidgetRole::Text
            },
            self.header,
        )
        .with_contrast(p.muted, p.surface, false)
        .with_semantics(s);
        let mut nodes = vec![header];
        if self.is_open() {
            let rows = self.rows(r.x, self.header.bottom(), r.width, r.bottom(), ctx);
            let count = rows.rest.map(|row| (row, self.missing(&rows)));
            for (n, (reason, row)) in self.reasons.iter().zip(rows.shown).enumerate() {
                let sign = if reason.raises {
                    "Raises it"
                } else {
                    "Lowers it"
                };
                nodes.push(
                    LayoutNode::new(
                        self.id.derived(n as u32 + 1),
                        "Reason",
                        WidgetRole::Text,
                        row,
                    )
                    .with_contrast(p.text, p.surface, false)
                    .with_semantics(
                        Semantics::new(AccessRole::StaticText)
                            .named(format!("{sign}: {}", display_text(&reason.text))),
                    ),
                );
            }
            if let Some((row, words)) = count {
                nodes.push(
                    LayoutNode::new(
                        self.id.derived(self.reasons.len() as u32 + 1),
                        "More reasons",
                        WidgetRole::Text,
                        row.intersection(&r).unwrap_or(Rect::ZERO),
                    )
                    .with_contrast(p.muted, p.surface, false)
                    .with_semantics(Semantics::new(AccessRole::StaticText).named(words)),
                );
            }
        }
        LayoutNode::new(self.id.derived(0), "Mood", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let h = self.header;
        let radii = CornerRadii::all(t.radii.md);
        if self.can_open() && (self.hover || self.pressed) {
            c.fill_rounded_rect(h, radii, if self.pressed { p.press } else { p.hover });
        }
        let side = Self::face(ctx).min(h.height);
        let face = Rect::new(h.x + s.s1, h.center().y - side * 0.5, side, side);
        let value = self.shown.value();
        // One calm hue for each scale: the meaning is in the face and the word.
        let inks = match self.scale {
            MoodScale::Confidence => Inks::new(t, 2, 0),
            MoodScale::Load => Inks::new(t, 6, 0),
        };
        let mut digest = Digest::new(self.scale as u64);
        digest.inks(&inks);
        digest.add((value * 512.).round() as u64);
        if self.known {
            picture(c, &self.cache, face, digest, ctx, |frame| {
                centered(frame, face, |pen| draw_face(pen, &inks, self.scale, value));
            });
        } else {
            c.fill_rounded_rect(face, CornerRadii::all(side * 0.5), p.surface_sunken);
            line_label(
                c,
                face,
                "?",
                t.type_scale.heading,
                FontWeight::SemiBold,
                p.muted,
                true,
            );
        }
        let arrow = if self.can_open() { s.s6 } else { 0. };
        let x = face.right() + s.s2;
        let width = (h.right() - s.s2 - arrow - x).max(0.);
        let line = font::line_height(t.type_scale.label);
        let top = h.center().y - Self::text_height(t) * 0.5;
        let name = text_w(self.scale.label(), t.type_scale.label, FontWeight::Regular).ceil();
        let word = Rect::new(x, top, width, line);
        line_label(
            c,
            word,
            self.word(),
            t.type_scale.label,
            FontWeight::SemiBold,
            p.text,
            false,
        );
        let wide = text_w(self.word(), t.type_scale.label, FontWeight::SemiBold) + s.s2;
        if wide + name <= width {
            line_label(
                c,
                Rect::new(x + width - name, top, name, line),
                self.scale.label(),
                t.type_scale.label,
                FontWeight::Regular,
                p.muted,
                false,
            );
        }
        // Five steps: whole ones are filled, the present one in part.
        let bar = Self::bar(t);
        let gap = s.s0_5;
        let w = ((width - gap * (STEPS - 1) as f32) / STEPS as f32).max(0.);
        let pill = CornerRadii::all(bar * 0.5);
        for n in 0..STEPS {
            let r = Rect::new(x + n as f32 * (w + gap), top + line + s.s1, w, bar);
            c.fill_rounded_rect(r, pill, p.surface_sunken);
            c.stroke_rounded_rect(r, pill, t.border_width(), p.border);
            let part = (value * STEPS as f32 - n as f32).clamp(0., 1.);
            let filled = (w * part).max(if n == 0 { bar } else { 0. });
            if self.known && filled > 0.5 {
                c.fill_rounded_rect(
                    Rect::new(r.x, r.y, filled.max(bar.min(w)), bar),
                    pill,
                    inks.mark,
                );
            }
        }
        if self.can_open() {
            chevron(
                c,
                Point::new(h.right() - s.s2 - s.s2, h.center().y),
                self.is_open(),
                p.muted,
                t,
            );
        }
        if self.is_open() {
            let width = Self::reason_width(self.bounds.width, ctx);
            let row = font::line_height(t.type_scale.copy);
            let rows = self.rows(
                self.bounds.x,
                h.bottom(),
                self.bounds.width,
                self.bounds.bottom(),
                ctx,
            );
            c.push_clip(self.bounds);
            if let Some(at) = rows.rest {
                line_label(
                    c,
                    at,
                    &self.missing(&rows),
                    t.type_scale.copy,
                    FontWeight::Regular,
                    p.muted,
                    false,
                );
            }
            for (reason, at) in self.reasons.iter().zip(&rows.shown) {
                let (x, y) = (at.x, at.y);
                let layout = Self::reason(&reason.text, width, ctx);
                let sign = Point::new(face.center().x + s.s2, y + row * 0.5);
                let arm = s.s1;
                c.draw_line(
                    Point::new(sign.x - arm, sign.y),
                    Point::new(sign.x + arm, sign.y),
                    t.focus_width * 0.75,
                    p.text,
                );
                if reason.raises {
                    c.draw_line(
                        Point::new(sign.x, sign.y - arm),
                        Point::new(sign.x, sign.y + arm),
                        t.focus_width * 0.75,
                        p.text,
                    );
                }
                for n in 0..layout.lines.len() {
                    let at = Point::new(x, y + layout.lines[n].bounds.y);
                    c.draw_text_line(&layout, n, at, p.text);
                }
            }
            c.pop_clip();
        }
        if self.can_open() && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(h, radii, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = EventResponse::IGNORED;
        match *e {
            Event::Tick { dt_ms } => {
                let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
                r.needs_repaint = self.shown.active();
                self.shown.advance(dt, &ctx.theme.motion);
            }
            Event::PointerMove(at) => {
                let over = self.can_open() && self.header.contains_half_open(at);
                r.needs_repaint = over != self.hover;
                r.cursor = over.then_some(CursorIcon::Pointer);
                self.hover = over;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.can_open() && self.header.contains_half_open(pos) => {
                self.pressed = true;
                r = EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed => {
                self.pressed = false;
                if self.header.contains_half_open(pos) {
                    self.toggle();
                }
                r = EventResponse::HANDLED_REPAINT;
            }
            Event::KeyDown { key, .. } if self.can_open() && ctx.is_focused(self.id) => {
                let act = match key {
                    Key::Enter | Key::Character(' ') => true,
                    Key::ArrowRight => !self.open,
                    Key::ArrowLeft => self.open,
                    _ => return r,
                };
                if act {
                    self.toggle();
                }
                r = EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                r.needs_repaint = true;
                self.pressed = false;
                self.hover = false;
            }
            _ => {}
        }
        r.request_tick |= self.wants_tick();
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        crate::widget::keyboard_action(self, target, action, ctx)
    }
}
